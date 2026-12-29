# MC68000 symbolic branch placement

The [Motorola Bcc](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=129),
[BRA](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=159) and
[BSR](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=163)
formats place a signed displacement relative to the opcode address plus two.
A zero low byte selects a signed extension word. The two available lengths
on MC68000 are two and four bytes. For a word BSR the return site is four
bytes past the opcode, distinct from the displacement base.

## Independent placement criterion

Take a contiguous list of instructions, one origin, labels on instruction
starts and a byte capacity. Each symbolic branch is fixed Byte, fixed Word
or Auto. All other lengths are fixed positive multiples of two. In a
complete assignment of widths, each start is the sum of all earlier lengths
plus the origin. The assignment must fit and every selected field must
reach its own label in logical address space.

The [Lean model](lean/Proofs/BranchLayout.lean) specifies this with signed
bit-vector witnesses in `Encodable`. It proves the following results.

- `legal_iff` connects the displacement ranges and selected lengths to
  those witnesses. `label` gives a unique instruction index at the
  target and places it strictly before the end.
- `span_mono` shows that growing instructions cannot shrink any span.
  In the Byte case, an adjacent destination stays at displacement zero
  while that branch stays short. Other width changes cannot rescue it.
- `fixed` bounds synchronous growth by the number of Auto sites.
  `schedule` allows any nonempty subset of currently forced promotions
  per step. Each schedule takes at most that many steps and, when no
  forced promotion remains, gives the same assignment.
- `feasible_iff` and `shortest` include the final capacity and fixed
  branch checks. If an assignment exists, the solution is legal and no
  instruction in it is wider than the corresponding instruction in any
  legal assignment.

The model assumes resolved local labels and fixed instruction order.
Alignment padding, reordering and interdependent instruction selection
are outside it. The assembler separately checks source admission,
placement, decoded targets and local control including bus aliases.
An absolute operand can still denote a different instruction after a
move. The caller owns its intended binding, external references and any
use of a return address as data.

## Public and symbolic checks

- `cargo test --locked -p m68000 --test layout_oracle` runs the
  [independent enumeration](../crates/m68000/tests/layout_oracle.rs).
  Each of three sites targets any of four executable labels. Five
  gap patterns and two size declarations give 640 programs. For each,
  examine all eight assignments, intersect the sets of long sites from
  the feasible assignments, and require that intersection itself to be
  feasible whenever a solution exists. Compare complete bytes and label
  addresses across the 24-bit bus boundary. A forced Byte can fail.
- `verification/check.sh assembly` includes a separate
  [Lean generator](lean/AssemblyInputs/BranchLayout.lean) and
  [Rust receiver](compare/assembly/branch_layout.rs). Three patterns
  of BNE, BSR and BRA targets, nine gaps and all 27 size combinations
  give 729 cases. Check every emitted byte and every movable label,
  or the rejection of an impossible forced Byte.
- `verification/check.sh kani assembly` includes the
  [Rust harnesses](../crates/m68000/src/assembler/proofs.rs).
  Check the arithmetic of both fields for arbitrary 32-bit addresses.
  For an initially valid short branch with even endpoints, choose
  monotone prior growth at each endpoint keeping the current field in
  range. Insert two bytes at a symbolic site, independently recompute
  both endpoints and check the update and candidate search window.
  These are local arithmetic checks. The queue and complete assembler
  are exercised by the public tests.

For a small counterexample to stopping after the first pass, place
BRA C, BSR exit, 62 NOPs, C at a BNE to itself, two more NOPs and
exit at a NOP. With all branches short the fields are +126, +130
and −2. Widening BSR moves C to +128 relative to the BRA base.
Both earlier branches must grow. The final fields are +130, +132
and −2. Forcing every site to Word would hit all labels but fail
the minimum-width check.
