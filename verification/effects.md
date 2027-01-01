# Instruction effects from manual fields

Run `verification/check.sh effects` for Lean and the public Rust comparison.
Run `verification/check.sh kani effects` for CPU implementation checks and
`verification/check.sh kani analysis` for derived addresses and register slots.
Each [Lean input](lean/EffectInputs.lean) is enumerated again by the
[Rust receiver](compare/effects/main.rs). It checks keys, result fields
and the end of the stream. A matched row checks only the named projection.
The [implicit access comparison](implicit.md) runs alongside these cases.
It derives both read and write occurrence from the instruction's paths.
No bus timing, memory contents or hardware exceptions are inferred.

## Interrupt recognition

[V30, V30MZ and 80386](../reference/profiles/x86.md) separate the
interrupt-enable bit from the delay at an instruction boundary.
[Lean](lean/Proofs/Interrupts.lean) proves that a list of ordinary
instructions and segment transfers preserves the bit and that another
ordinary instruction restores recognition to that value. The model
admits both possible flag values for POP(F). Its
[2,190 traces](lean/EffectInputs/Interrupts.lean) use three initial states,
two ordered instructions and a final NOP. For each step,
[Rust](compare/effects/interrupts.rs) compares the sets of possible flag
and recognition values separately. These checks assume normal completion.
They do not predict delivery, protected-mode faults, NMI or debug events.

## WonderSwan shift and rotate inputs

The [V30MZ flag rules](../reference/profiles/x86.md#nec-v30mz) use
the [WonderSwan CPU tests](https://github.com/FluBBaOfWard/WSCpuTest/blob/33e0d3b50b244659c423d64858ea7cf15a089d93/README.md#rol)
where the NEC summary leaves the result open or disagrees with the
individual instructions. [Byte cases](../crates/v30mz/tests/shift_flags.rs)
check both semantic entry points. The CL cases compare the intersection
of the zero and nonzero effects with unconditional accesses and their
symmetric difference with conditional accesses.

The [two Kani checks](../crates/v30mz/src/semantics/effects.rs) vary AL
and the count byte independently. Both change just the incoming CY.

- For `SHL AL,imm8`, compare the two overflow results against the
  MZ carry input rule. Check the write occurrence for AL and each
  arithmetic flag. Public tests on all 256 immediate bytes construct the
  instruction and check its final MZ flag accesses, including the
  [count-zero path](x86-status.md#zero-shift-count).
- For `RCL AL,CL`, rotate the nine-bit ring and compare AL and V.
  Kani checks the public semantics at 0001:0000 with interrupts enabled.
  The byte test verifies the typed input against the constructor and
  the `D2 D0` decoding.

The arithmetic supplies an independent test of input dependence. These
checks cover static accesses. They do not certify runtime flag values.

## SH-2 and SH-4

[Renesas SH-4 Table 7.10 and §§9.28–9.29](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=182)
give FCNVSD from FPUL with low byte AD and FCNVDS to FPUL with BD.
[SuperHEffects](lean/Proofs/SuperHEffects.lean) proves both directions of the
correspondence between the constructor and an independent reading of the
fixed bit fields. Swapping AD and BD preserves uniqueness but breaks that
theorem. Four `fpul-map` rows compare the complete lists of conversion words,
directions and lanes from all 65,536 public decoder inputs in each PR/SZ
profile. This also detects unexpected aliases outside the two families.
The [384 cases](compare/effects/superh.rs) vary both opcodes, all 16 selectors,
all four PR/SZ profiles and three floating-bank contexts. Require PR=1,
SZ=0 and an even selector. Check both lanes, FPUL, the exception Cause
write and conditional read-modify-write of sticky Flag bits. The [manual-word tests](../crates/sh4/tests/source_conversions.rs)
also start directly from the two typed forms, so a symmetric reversal
cannot pass by round trip.

The conversion rows also check DN and RM separately. Lean compares
truncation with nearest-even on positive normal significands in [1, 2).
The greatest source significand in this interval distinguishes the
rounding modes exactly when some such significand does. This tests
the precision change. It does not specify full floating-point results.
[Raw words](../crates/sh4/tests/fpscr_inputs.rs) also check the
unconditional inexact update for FIPR and FTRV against scalar FADD.

For [cache and queue operations](../crates/sh4/tests/cache_effects.rs),
check the roles of the requested block, displaced dirty line and store
queue destination independently of list order. The [Kani address proof](../crates/sh4/src/semantics/effects.rs)
counts blocks per area and uses block parity to select QACR. It checks
arbitrary Rn, MMUCR and QACR inputs, including refusal to resolve a
translated queue address or reconstruct the old tag from Rn.

[SH-2 MAC](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=205)
and [SH-4 MAC](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=345)
read through Rn, advance it, then read through Rm. Lean proves the
same-register case advances twice and reads consecutive operands. The two
entry-relative address expressions are distinct for every positive width.
`MAC.W` accesses MACH only when SR.S is clear. The extra saturated
overflow indicator in the [SH-1 pseudocode](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=211)
does not apply on SH-2. See [SH-4 MAC.W](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=350).
The 6,144 [integer cases](lean/EffectInputs/SuperH.lean) cover every
Rm/Rn pair on SH-2 and two known SH-4 banks, MOV.B/W/L with predecrement
or postincrement and MAC.W/L. Compare symbolic storage sets, a **multiset**
of resolved spans and both resulting GPR facts. Check preservation of all
other initialized GPRs. The storage protocol does not order distinct reads.

Kani checks the [F-group decoder and encoder](../crates/sh4/src/codec/effects.rs)
against the two manual fields and [DR lane selection](../crates/sh4/src/semantics/effects.rs)
for each bank. [Operand proofs](../crates/program-analysis/src/proofs/operands.rs)
start with the two typed addresses and check both MAC reads including
overflow, misalignment and unresolved low-register SH-4 banks.

For [SH-2 PC-relative slots](../reference/profiles/superh.md#sh-2), Lean
proves exactly when BT/S and BF/S yield a shared address modulo 2³².
MOV.W requires zero displacement. A longword form can also coincide
when the two destination addresses differ by two bytes. The 6,144 rows
exercise every signed branch byte at both halfword alignments across
wraparound, with literal fields zero and 255. [Kani](../crates/sh2/src/semantics/effects.rs)
quantifies over aligned destinations and all literal fields.

For [SH-2 TRAPA and RTE](../crates/sh2/tests/exception_frame_alias.rs),
decode both words and check which frame each accesses. The
[frame proof](../crates/sh2/src/semantics/effects.rs) lays out SR and PC
as two longwords in wider arithmetic. It checks every pair of byte
offsets at a shared entry R15, including address wrap, and checks that
using the decremented R15 on return recovers the saved PC address.
This does not establish that an intervening handler preserves R15.

## Stack and frame operations

[StackEffects](lean/Proofs/StackEffects.lean) and the
[stack receiver](compare/effects/stack.rs) use these sources.

- [Toshiba CALL/CALR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=18),
  [LINK and MULA](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=19),
  [POP/PUSH, RET and UNLK](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=5).
  The 139 TLCS-900/H rows check A, F and SR, five CALR displacements,
  all CALL and RET conditions, and eight current registers in four banks
  for LINK, UNLK and MULA. MULA uses two distinct word pointers.
  Kani checks [call control and stack effects](../crates/tlcs900h/src/semantics/effects.rs)
  separately. The executable cases select the actual operand widths.
- [NEC PREPARE pp. 120–121](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=120)
  and [V30MZ p. 15](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=15).
  Lean proves the saved word count and exact distances below the original
  BP and SP. Expand every reported segment into individual words in 1,024
  rows covering both variants, all raw levels, and local sizes 0 and 65535.
  Kani checks [every byte in the signed displacement domain](../crates/v30/src/semantics/effects.rs)
  and [MZ level normalization](../crates/v30mz/src/semantics/effects.rs).
- [WDC W65C816S](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=50).
  Check PHA/PLA, PHX/PLX and PHY/PLY in all four native widths and
  emulation mode. The 30 rows compare the operand view, S, stack width,
  direction and N/Z effects. Kani checks [operand selection](../crates/w65c816/src/semantics/effects.rs)
  at all M/X combinations and also covers fixed-width bank and D operations.
  For a page-wrapped frame and a bank-zero operand, Kani checks definite
  alias answers at arbitrary S against individual byte addresses. The
  [mode tests](modes/stack/mos.rs) also check when disagreement across
  S values requires an unknown result.

## Register lists

[Multiple](lean/Proofs/Multiple.lean) proves that the number of lower
selected registers gives a strictly ordered, gap-free packing. Relate
predecrement order to offsets from the final low address. For ARM, every
byte in the aggregate span belongs to a selected register's word.
The [public comparison](compare/effects/multiple.rs) uses 25 masks
including empty, all singletons, alternating masks and the full list.

- [MC68000 MOVEM](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=232)
  uses 300 combinations of word and longword, predecrement store and
  postincrement load, A2, USP and SSP. Check the decoded mask, register
  effects including full-width word loads, element width, count, stride,
  memory direction, resolved range and updated base. An empty mask
  retains a zero-count operand without certifying an access.
  [Kani](../crates/m68000/src/codec/effects.rs) checks every mask and
  register for both MOVEM.L A7 encodings.
  The [individual transfer checks](compare/effects/movem_words.rs) add
  2,112 cases covering 16 opcode/EA forms, two widths, three A7 states
  and 22 masks. [Lean](lean/EffectInputs/MovemWords.lean) walks the
  encoded bits and advances an operand cursor. Compare each register,
  value treatment, extent and final base with both public queries.
  The [stack cursor test](../crates/program-analysis/tests/m68000_memory/movem_masks.rs)
  decodes all 65,536 mask words for each of four A7 opcodes in user mode.
  [Stack correspondence](lean/Proofs/MovemWords.lean) relates mirrored
  save and restore positions for every matching mask and width. It also
  characterizes which 32-bit values survive a word save and reload.
- [ARM DDI 0100I A4 LDM/STM and A5.4](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf#page=482).
  The 3,200 ARM7TDMI cases vary IRQ/FIQ, AL/NE and every P/U/S/W/L
  combination at SP. Check admission under the profile's defined-value
  policy, user and current bank effects, SPSR restoration, branch category,
  occurrence, range on execution and post-state of SP. Kani checks
  [all 25 block fields below the fixed encoding](../crates/arm7tdmi/src/codec/effects.rs)
  for AL and [register enumeration](../crates/arm7tdmi/src/semantics/effects.rs)
  on arbitrary masks.
- [Thumb PUSH and POP](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a)
  (A7.1.49–50). All 511 nonempty lists in each direction and IRQ/FIQ
  give 2,044 rows. Both ARM7TDMI and ARM946E-S must match the selected
  bank, memory extent, direction and final SP. [Lean](lean/Proofs/Transfers.lean)
  distinguishes addresses relative to a common incoming SP from those
  of a POP after a PUSH. [Kani](../crates/arm7tdmi/src/semantics/effects.rs)
  compares block overlaps for all pairs of P/U modes and word counts.

The [register-list comparison](compare/effects/arm_words.rs) also checks
each physical register and its four bytes in both ARM implementations.
[Lean](lean/Proofs/ArmWords.lean) proves unique byte ownership and
correspondence between matching LR saves and PC restores. The
[14,834 rows](lean/EffectInputs/ArmWords.lean) include 3,584 ARM-state
cases, 7,154 Thumb stack cases across seven modes and 4,096 Thumb
multiple transfers in IRQ. They include profile rejections. The
[long sweep](modes.md#arm-register-lists) crosses every mask with all P/U/S/W/L
fields at two specific ARM entry points. See [the public API](../reference/analysis/arm-words.md)
for the separate Kani bounds and assumptions.

## Allegrex VFPU

[Profile](../reference/profiles/allegrex-vfpu.md) · [Sony VFPU User’s Manual](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf#page=33)

[Register views](modes/vfpu_storage.rs) label cells by scalar register
number and check every ordered pair of the 3,072 potential vector, lane
and matrix views. Of these, 1,936 have a physical mapping. Use the
coordinate rules of §§2.3, 8.1 and 8.3 together. The printed tables
contain discrepancies. For instance, R512.T begins at S512 and covers
85, 86, 87. Encoding 33 names E001.T in bank zero, and 111 names R323
for P and Q. The reverse entries E710 and R333 on pp. 105–106 would
select another bank or an unavailable starting coordinate.

[Repeat checks](modes/vfpu_repeat.rs) cover 31,522,816 words with
inactive prefixes. Vary all three seven-bit fields for 14 forms, both
fields for VMMOV and 33 unary forms, and both fields with all 32
immediates for VROT.P/T/Q. Compare the destination against each
named input per §§5.5, 8.2. An unavailable matrix view does not establish
disjointness. [Directed cases](../crates/allegrex/tests/vfpu_repeat.rs)
also check raw encodability and checked assembly.

[Lean](lean/Proofs/VfpuViews.lean) relates the quad intersection predicate
to a shared physical point. [Rust](compare/effects/vfpu.rs) checks 128
lane orders and 16,384 register pairs using VSIN.Q, VQMUL.Q and VHTFM4.Q.
[Kani](../crates/allegrex/src/semantics/effects.rs) varies the lane,
both quad indices and the VHTFM4.Q matrix bank and orientation.
No comparison uses floating-point results.
