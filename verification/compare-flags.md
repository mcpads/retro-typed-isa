# Comparisons feeding status branches

Start from the instruction tables. [SH-2 §6](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=172)
and [SH-4 §9](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=255)
compare Rn against Rm. GE/GT use signed order and HS/HI unsigned
order. STR tests corresponding bytes. EQ sign extends the immediate,
TST zero extends it. [BT/S and BF/S](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=251)
read T before the slot and execute it on either outcome.

For [6502 CMP, CPX and CPY](https://www.masswerk.at/6502/6502_instruction_set.html#CMP)
and [W65C816 table 5-5](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=32)
use register minus operand, with no carry input. C indicates no borrow,
Z equality and N the high bit of the reduced difference. V survives the
comparison. M gives the accumulator width and X the index width.

[Lean](lean/Proofs/CompareFlags.lean) relates the MOS residue to intervals
of the full difference and the raw selector bits to flag predicates.
It relates the SH signed order to unsigned order by sign group, and
corresponding byte equality to a zero byte of the XOR. It checks both
T inputs and both slot output values for each delayed selector.

[Input rows](lean/AnalysisInputs/CompareFlags.lean) and the
[public API receiver](compare/analysis/compare_flags.rs) enumerate cases
independently. Run `verification/check.sh analysis`.

* RP2A03 CMP followed by BCC covers all 65,536 byte pairs.
* For every status branch and all three immediate comparisons, cross
  seven boundary values per operand at each width. Check 8-bit cases on
  RP2A03 and every applicable W65C816 mode including emulation. Check
  16-bit cases on both applicable native modes. CLV supplies a known V.
* Cross 15 input words per source with nine CMP forms, two TST forms,
  SETT, CLRT and four branch opcodes on SH-2 and all four SH-4 PR/SZ
  profiles. Observe the incoming T, decision and outgoing T, using CLRT
  in the BT/S slot and SETT in the BF/S slot.

The [regression tests](../crates/program-analysis/tests/compare_flags.rs)
check untracked inputs, overwrites, ambiguous joins, operand width,
bank choice and the original control edges. No hardware or interrupt
timing follows from these checks.
