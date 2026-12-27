# Checked assembly

Run `verification/check.sh assembly` for the audited Lean models and
[public comparisons](compare/assembly/main.rs). Run
`verification/check.sh kani assembly` after [setup](README.md#run-the-checks)
for the symbolic Rust checks. Both concern [checked assembly](../reference/assembly.md).
A standalone codec has no source inventory.

## Local direct control

[LocalControl](lean/Proofs/LocalControl.lean) separates byte offsets
from architectural addresses. It proves the exact entry and external
conditions. In a sorted disjoint layout a local destination has at most
one matching start and cannot lie inside an instruction. Names do not
change the classification of an interior byte. Naming the end makes
that address a local rejection. An unnamed external destination leaves
an obligation for the caller.

[Local cases](lean/AssemblyInputs/Local.lean) cover the following domains.

- [Search](compare/assembly/local.rs) varies every choice of code or
  data in four two-byte cells, ten destination offsets, two banks,
  present or absent offset and two or zero names at the end. All
  1,280 rows check both direct and linked transfers, the exact index
  for a hit and diagnostic labels for a rejection. Some projections
  intentionally disagree with the architectural address.
- [Assemblers](compare/assembly/profiles.rs) use the instruction formats in
  [addresses](addresses.md), [variable-length profiles](variable.md) and
  [condition profiles](condition-profiles.md). Six [layouts](compare/assembly/layout.rs)
  cover one direct and one linked instruction per configuration across
  all 20 CPU crates. Include both Gekko and 750CL, both VR4300 FR
  states, both 80386 code sizes, ARM and Thumb on both ARM profiles,
  SH-4 PR=SZ=0 and W65C816 native M16/X16. At offset eight place an
  instruction, a named end, an unnamed end or, where supported, the
  same instruction bytes declared as data. Also target the first
  aligned interior unit of each wider branch. Use numeric operands and
  repeat named cases with symbolic operands except on 80386. Check
  output bytes, instruction starts, alias order and rejected sites.
- [Coordinates](compare/assembly/coordinates.rs) varies a far jump or
  call from offset zero through every byte of the instruction and
  following NOP, the named end and one byte beyond it. Repeat with
  a different W65C816 bank, V30 or V30MZ segment, or 80386 selector
  in both code sizes. Nine SH-4 BT destinations include padding,
  both halves of a longword literal, the named end and an external PC.

[Local Rust harnesses](../crates/typed-isa-core/src/assembly/proofs.rs)
compare the real search with linear membership for zero through four
ordered single-byte starts at arbitrary in-bounds offsets. The size,
offset and two-component addresses are symbolic. A second harness uses
no instructions, one label at the end and an optional target offset.
Unwinding assertions are enabled. Architectural projection and layout
by the individual assemblers are exercised on the public cases above.
