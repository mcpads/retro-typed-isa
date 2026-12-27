# Branches and PC-relative references

Run `verification/check.sh addresses` from the repository root. This runs
the [Lean checks](README.md#run-the-checks) before streaming address cases.
The normal `compare` command includes this stream. Use `verification/check.sh kani`
for symbolic checks on the Rust paths.

The checks cover selected forms in all 20 CPU crates. The following
pages give the exact input domains and sources for each group.

- [Core branch cases](#public-rust-api-comparison) and [Kani domains](#kani-domains)
- [VR4300, R5900, ARM946E-S, V810, Gekko and PowerPC 750CL](risc.md)
- [Z80, HuC6280, TLCS-900/H, MC68000, V30, V30MZ and 80386](variable.md)

## Address models

A signed field of width `n > 0` followed by `s` zero bits denotes a byte
distance. [Displacement](lean/Proofs/Displacement.lean) proves that widening
preserves the signed value. Lowering a distance succeeds exactly when
the field can represent it. This excludes both lost low bits and out-of-range
quotients.

[Branch](lean/Proofs/Branch.lean) relates the fixed instruction bits, field
and destination in both directions. With modular arithmetic the field and
its low zeros must fit the address width. With checked arithmetic the final
sum must fit. For example, an ARM branch at `0xfffffffc` with displacement
`-8` can reach itself even though its biased PC exceeds 32 bits. A possible
fallthrough off the end still invalidates placement.

## Public Rust API comparison

[Lean](lean/AddressCases.lean) supplies the field, instruction bits, byte
displacement and address. The [receiver](compare/addresses/main.rs) enumerates
the required PCs, fields and instruction choices separately. It requires
exact operands, bytes, direct destinations and the applicable fallthrough,
delay slot and return site. Literal cases check the reference kind and width.
A shared row can exercise several CPU profiles. A dash can mark a rejected
placement or a condition with no taken edge. Each receiver checks which
case applies. The row count does not count individual assertions.

### PS1 and PSP

BEQ adds a signed word displacement to PC + 4. J and JAL take the high
four bits of PC + 4, including at a 256 MiB region boundary.
The [MIPS comparison](compare/addresses/mips.rs) covers every BEQ a0,t0
displacement at three PCs and five J and JAL indices at three positions
in each of the 16 regions. It also checks misaligned, out-of-range and
wrong-region targets.

See [IDT R30xx Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf),
[MIPS32 BEQ](https://pages.hmc.edu/jspjut/class/f2013/e155/docs/MIPS32InstructionSet.pdf#page=68),
[J](https://courses.cs.washington.edu/courses/cse378/documentation/MIPS32_Architecture_For_Programmers_Volume_II.pdf#page=123),
[region and index proofs](lean/Proofs/MipsJump.lean).

The [primary opcode proof](lean/Proofs/Primary.lean) justifies filtering
masked selectors on their high six bits. The [Allegrex decoder](../crates/allegrex/src/codec.rs)
precomputes which primary opcodes could match a VFPU descriptor. Its
64-entry index is tested with full-word witnesses. The independent
[manual coverage tests](../crates/allegrex/tests/manual_vfpu_coverage.rs)
still check the instruction forms and operand decoding.

### SH-2 and SH-4

Branches add a signed halfword displacement to PC + 4. MOV.W uses a
halfword offset. MOV.L and MOVA use a word offset and a word-aligned
base. MOVA produces an address without reading the referenced word.

The [SH comparison](compare/addresses/superh.rs) checks every field of
BRA, BSR, BT, BF, BT/S, BF/S, MOV.W and MOV.L to R3, and MOVA at four
PCs. It uses big-endian SH-2 and little-endian SH-4 with PR=SZ=0, and
checks rejection one step beyond both signed 12-bit limits.

See [SH-2 branch table](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=120),
[SH-2 MOV](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=218),
[SH-4 §§7,9](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=172),
[literal proofs](lean/Proofs/Literal.lean).

### ARM7TDMI

ARM uses PC + 8. Thumb uses PC + 4. For Thumb BL, the first halfword
supplies the signed high part and the second supplies the low part.
The [comparison](compare/addresses/arm.rs) uses four PCs per state in
IRQ mode. Standalone decoding, placement and semantics have separate
checks, including [invalid distances and malformed pairs](compare/addresses/arm/invalid.rs).

- ARM B, BL and BNE cover zero, all ones, each single bit and its
  complement. LDR r3 from PC covers all 12-bit offsets in both directions.
- Thumb BNE, B and LDR r3 from PC cover every field. Thumb BL combines
  each high field with both extreme lows and each interior low with both
  high fields at the sign change.

See [ARM DDI 0100I A4.1.5](https://wydawnictwo.btc.pl/wp-content/uploads/2024/11/arm_architecture_reference_manual.pdf#page=161),
[Thumb formats 6, 16, 18, 19](https://www.ece.uvic.ca/~ece255/lab/docs/ARM7-TDMI-manual-pt3.pdf#page=40),
[pair proofs](lean/Proofs/ThumbLink.lean),
[ARM placement and storage](../reference/profiles/arm.md#arm7tdmi).

### SM83, RP2A03 and W65C816

Relative branches start at the next PC. The W65C816 keeps the program
bank even for the signed 16-bit BRL displacement. Its public semantics
requires the sequential PC to remain in the bank.

The [16-bit PC comparison](compare/addresses/short_pc.rs) covers all
JR forms, all eight 6502 conditions and W65C816 BRA for every 8-bit
field at five PCs. BRL covers every 16-bit field at two PCs. W65C816
uses native M8/X8 in bank 0x91 for these cases. Another 2,304 cases
exercise BRA, BNE and BRL in every bank. They distinguish wrapping the
target in either direction from crossing the bank with the sequential PC.

See [SM83 JR](https://rgbds.gbdev.io/assets/files/gbz80.7-3e0da009f1eaa6b1f5f0ecb73df70ae1.pdf#page=10),
[6502 relative addressing](https://www.masswerk.at/6502/6502_instruction_set.html),
[W65C816 §§3.5.20–21](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=22),
[bank proofs](lean/Proofs/Bank.lean).

## Kani domains

These checks call the Rust APIs directly. See the [condition checks](condition-kani.md#core)
for the related operand, edge and delay slot domains. Loop unwinding
assertions remain enabled.

- [ARM7TDMI](kani/branch/arm.rs) covers all 15 ARM B/BL conditions, all
  14 Thumb conditional branches and every Thumb BL pair with any 32-bit
  PC and every displacement field. It checks unplaced bytes and
  `relative_branch_target` for same-state transfers in IRQ mode. The
  helper alone does not check the complete source extent or fallthrough.
- [MIPS](kani/branch/mips.rs) uses word-aligned 32-bit PCs for PS1 and
  PSP BEQ, BNE and J/JAL, plus BEQL and BNEL on PSP. Relative codecs
  cover all register pairs. The separate lowering check uses BEQ a0,t0
  and J/JAL with any 32-bit target.
- [SH-2 and SH-4](kani/branch/superh.rs) covers typed branch and literal
  address calculations for all halfword-aligned PCs and all fields of the
  forms listed above. Register destinations for MOV.W and MOV.L use R3.
- The [16-bit PC checks](kani/branch/short_pc.rs) cover all four SM83 JR
  conditions and eight RP2A03 flag branches for every PC and signed
  byte. W65C816 BRL uses every program bank, PC and signed 16-bit
  displacement in native M8/X8 mode. It checks
  the exact bank boundary error when the next PC would leave the bank.
  The bound of 132 covers the opcode scan through BRL at index 0x82.

The proofs concern the specified models. Instruction selection, actual
branch decisions, slot execution, mapped memory, register contents and
device behavior remain outside the claims.
