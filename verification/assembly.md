# Checked assembly

Run `verification/check.sh assembly` for the audited Lean models and
[public comparisons](compare/assembly/main.rs). Run
`verification/check.sh kani assembly` after [setup](README.md#run-the-checks)
for the symbolic Rust checks. Both concern [checked assembly](../reference/assembly.md).
A standalone codec has no source inventory. The same Kani group covers
[delay slot routing](paths.md#slot-effects-and-call-summaries).

For MC68000 see [symbolic branch sizing](branch-layout.md) for
the independent layout oracle, minimum widths and cascading promotions.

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

## Incoming state

[Settlement](lean/Proofs/Settlement.lean) proves when two W65C816 native
states agree after any list of REP and SEP instructions. A differing bit
needs at least one writer. A reverse search specifies the final value from
the last selecting instruction, retaining the initial bit if none exists.
Emulation cannot converge with native mode.
The admission theorem also requires that a declared set contain the
actual arrival, even when this arrival equals the lowering mode.

- [Public cases](compare/assembly/settlement.rs) check the
  [model](lean/AssemblyInputs/Settlement.lean) with all five lowering
  modes, 31 nonempty subsets and ordered pairs of the eight M/X updates.
  They check deduplication, intermediate widths and the settled entry.
  Numeric and symbolic BEQ target the same aliased entry with each
  arrival and declaration, including no declaration. Extra cases vary
  LDA and LDX widths, indexing, PLP, XCE, BRA, data and assumptions.
- [Rust harnesses](../crates/w65c816/src/semantics/arrival.rs) check both
  writes with arbitrary masks, operand lengths and the unknown successors.
  See [W65C816S](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf),
  Table 5-5 and sections 7.8.3 and 7.10.

[Arrival](lean/Proofs/Arrival.lean) separates immediate transfer from the
two obligations on a taken delayed edge. The source must agree with
the slot and the slot must supply the required successor. The
[inputs](lean/AssemblyInputs/Arrival.lean) also model branch exchange.

- [Delayed edges](compare/assembly/slots.rs) vary all SH-4 PR/SZ
  triples on BRA, BSR, BT/S, BF/S, BT and BF. Slots are NOP, either
  FPSCR load and, at PR=0, FSCHG or FRCHG. At single precision,
  FSCHG must preserve PR and switch between four and eight bytes.
  The [SH-4 harness](../crates/sh4/src/semantics/arrival.rs)
  checks the BTS slot and the effects of these instructions. See
  [SH-4 Software Manual](https://www.renesas.com/en/document/mas/sh-4-software-manual),
  FSCHG, FRCHG and LDS.
- For both VR4300 FR profiles the same driver checks BEQ, BEQL, J and
  JAL with eight slot choices. A taken likely branch executes the slot.
  [Jump, branch](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=369)
  and [ERET](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=434)
  must give a placement error even for a nested BNEL with identical
  operands. NOP and SYNC supply the required FR state. A missing slot,
  embedded data and BREAK cannot supply that state for a local target.
  For each branch and FR setting, cross
  direction, width, rt and rd in 32,768 additional rows. [The slot
  model](lean/Proofs/Arrival.lean) distinguishes a reserved selector,
  an undefined doubleword transfer, a valid write that loses FR and a
  preserved profile. In particular DMTC0 Status is undefined and MTC0
  Status loses the profile. The [VR4300 transfer harness](../crates/vr4300/src/semantics/arrival.rs)
  checks both five-bit fields, both widths and each direction. It checks
  the complete CP0 read and write masks, GPR use and loss of FR on the
  slice passed to the public implementation. The slice builder has no
  FR parameter. The [public transfer tests](../crates/vr4300/tests/cp0_transfers.rs)
  check the assembled access list in both FR profiles, including
  read-only destinations and the timer acknowledgement in Cause.
  A second harness crosses equality and inequality with the likely bit, every
  operand pair and every displacement. It checks annulment, placement
  under J and JAL, and the distinct SYNC and ERET slot rules. See the
  [VR4300 manual](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf),
  chapters 6 and 7. This checks loss of a static profile on a Status
  write. It does not determine the value actually written.
- [ARM7TDMI](compare/assembly/exchange.rs) exercises all BX operands
  and supported predicates in ARM and Thumb, including misalignment,
  wrapping pipeline reads and failed-predicate fallthrough. A BX PC
  entering local Thumb code has the wrong state. A general-register BX
  stays indirect. Check separately supplied operands against BX and
  ARM-state LDR pc across all processor modes. [Rust harnesses](../crates/arm7tdmi/src/semantics/arrival.rs)
  use symbolic words, read addresses and word-aligned BX PC sites.
  See [ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf),
  A4.1.10, A4.1.23 including Use of R15 on A4-45, and A7.1.19.

Theorems concern these state projections. No claim follows about the
value of a runtime register, incoming paths absent from the assembly
or execution of the program as a whole.
