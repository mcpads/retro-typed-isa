# Relative branches in variable-length instructions

[Run the checks](README.md#run-the-checks) · [Address models](addresses.md)

[RelativePc](lean/Proofs/RelativePc.lean) separates the displacement
base from the sequential successor. It proves that a byte displacement
can be recovered from the wrapped destination when the signed field fits.
The [classic CPU cases](lean/AddressInputs/Classic.lean) and [segmented
cases](lean/AddressInputs/X86.lean) supply instruction bytes, displacement
and target. For large fields the bit cases include zero, all ones, each bit
alone and each bit cleared in an otherwise full field.

## Z80 and HuC6280

[Z80 interrupt tests](../crates/z80/tests/flip_flops_and_refresh.rs)
check IFF2 liveness at both load instructions. At any entry PC,
[`z80_enable`](kani/variable/classic.rs) checks both flip-flop writes
and the interrupt delay write for DI and EI, with NOP as a control.
The check covers dependencies only. It does not prove interrupt timing.

[Zilog UM0080, JR and DJNZ](https://www.zilog.com/docs/z80/um0080.pdf#page=279)
and the [HuC6280 relative branches](https://raw.githubusercontent.com/MiSTer-devel/TurboGrafx16_MiSTer/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf#page=24)
add a signed byte to PC + 2. A [HuC6280 zero-page relative](https://raw.githubusercontent.com/MiSTer-devel/TurboGrafx16_MiSTer/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf#page=14)
instruction reads the zero-page address before the displacement, moving
the base to PC + 3. [BSR](https://raw.githubusercontent.com/MiSTer-devel/TurboGrafx16_MiSTer/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf#page=33)
saves the address of the last instruction byte. Its return site in the
control flow is PC + 2, where execution resumes.

The [comparison](compare/addresses/eight_bit.rs) covers all signed bytes
at five PCs. Z80 includes unconditional JR, the four conditional forms
and DJNZ. HuC6280 includes eight flag branches, BRA, BSR and all 16
BBR/BBS bit selectors. It checks the logical byte read at 0x205A and
the cleared T flag on successors for all three input T states.
[Kani](kani/variable/classic.rs) checks DJNZ and BBS7 with every PC
and signed byte. BBS7 starts with T set and varies the zero-page operand.

For [BRK and PHP](../reference/profiles/6502.md#huc6280),
[`hudson_stacked_inputs`](kani/variable/classic.rs) varies the PC and
two status bytes. It compares the difference between their stacked
images with the changed bits selected by the public read set. T at
entry is either known from the first byte or unknown. The check covers
software pushes only.

The [T-state test](modes/mos/hudson_state.rs) checks all 234 documented
selectors in each of the three entry states. Hudson H8-5 limits uses of
incoming T to AND, ORA, EOR and ADC. The software manual lists nine
forms of each. BRK and PHP write T without consuming it.

Separate [block-transfer and port harnesses](kani/variable/classic.rs)
vary three 16-bit words together for each HuC6280 block transfer.
The five selectors and six operand bytes are checked independently
against raw and placed owned encodings and both borrowed encoders.
The port harness checks Z80 port addressing, including the B decrement
before block output.

The indexed BIT harness uses Zilog's [IX format](https://www.zilog.com/docs/z80/um0080.pdf#page=261)
and [IY format](https://www.zilog.com/docs/z80/um0080.pdf#page=263).
It varies the index, displacement, PC and typed bit selector. A literal
table of the eight documented terminal bytes supplies the decoder input
and the expected owned, borrowed and buffered encodings independently.
Selectors above seven must fail without writing to caller storage.

## TLCS-900/H

For [LDC](../reference/profiles/tlcs900h.md#ldc-control-registers),
[Lean](lean/Proofs/ControlRegisters.lean) derives the three sets of
selector starts from named register spans and excludes every DMA hole.
The field stream covers both directions at all eight compact registers.
[Kani](kani/variable/control.rs) checks all control codes at compact
register 7 for each direction and width. A second
[harness](../crates/tlcs900h/src/semantics/effects.rs) compares the
storage relation of arbitrary control views to half-open intervals.
The [75 by 75 matrix](../crates/tlcs900h/tests/control_storage.rs)
compares actual access facts with physical byte sets.

[JP and CALL with a short absolute address](../reference/profiles/tlcs900h.md#address-operands)
use the unsigned 16-bit field as the whole target. Lean proves both
the little-endian layout and zero high byte. The address stream checks
all fields at PC `FFFFFFH` and bit cases at four other PCs, including
the return site of each CALL. [Kani](kani/variable/classic.rs) checks
the typed transfers with arbitrary 24-bit PCs, targets and bank context.

For the long forms, [the selector fixtures](identity/tlcs.rs) supply
the target and wire bytes separately. The `tlcs_long_targets` harness
uses an arbitrary 32-bit operand at PC zero. It requires `1B` for JP or
`1D` for CALL followed by three little-endian bytes, even when the
target fits in 16 bits. It checks both owned encoders, both borrowed
encoders and the borrowed decoder. Above `FFFFFFH` the encoders must
report the original out-of-range value without invoking a consumer.

[Toshiba JR and JRL](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=5)
use PC + 2 and PC + 3. [CALR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=19)
uses PC + 3 for both the relative base and the return site.
[LDAR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=9)
uses PC + 4 for the reference but ends at PC + 5. Its last byte selects
the register and width. The Lean model proves the five-byte layout and
the relation between the reference base and the next instruction.

The [comparison](compare/addresses/tlcs.rs) covers all JR fields and
JRL bit cases for every condition at five PCs. Condition 0 continues
without a transfer. Condition 8 has no fallthrough. It also covers every
CALR field where the next PC wraps to zero, bit cases at the other PCs,
and LDAR bit cases for both widths and all eight selectors.
[Kani](kani/variable/classic.rs) checks typed CALR and LDAR with all
24-bit PCs, known banks and signed 16-bit displacements. LDAR also varies
the destination width and register and must produce one address reference
and one register write.

## MC68000

[Motorola Bcc](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=129),
[BRA](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=159),
[BSR](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=163)
and [DBcc](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=194)
use PC + 2. A zero byte in Bcc, BRA or BSR selects an extension word.
On this CPU 0xFF still encodes −1. The Lean model proves sign extension,
the offset relative to the BSR.W return site and preservation of parity
when projecting the 32-bit logical address onto the 24-bit bus.

The [comparison](compare/addresses/m68k.rs) checks every nonzero byte
and word bit cases for all selectors at five PCs and all three privilege
states. It adds all BSR.W displacements with the return site at zero
and DBcc D0 word bit cases. A reachable odd destination is a
[fetch error](https://www.nxp.com/docs/en/reference-manual/MC68000UM.pdf)
reported with its logical address. DBT has no such edge. The raw codec
must still preserve the field. [Kani](kani/variable/classic.rs)
checks BSR.W with every even PC and signed word in user mode.

## V30, V30MZ and 80386

[Segmented](lean/Proofs/Segmented.lean) proves that CS is retained,
that the displacement is recoverable at the chosen offset width and that
the final source byte may occupy the last byte of the selected window.
The [NEC comparison](compare/addresses/vseries.rs) uses five CS and IP
pairs for [BNZ](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=48),
[BR](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=54)
and [CALL](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=62)
in native V30 and [V30MZ](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=44).
It covers all short fields, all CALL displacements ending at IP zero and
near bit cases elsewhere. Both profiles retain CS on a wrapping offset
and consume the interrupt inhibition following STI.

The [V-series checks](compare/nec.rs) compare `decode_one` with
`decode_with_semantics` and exercise `semantics` on the standalone
instruction. The selected branches reproduce the original bytes exactly,
so the two analysis paths must use the same length. This condition need
not hold for redundant prefixes or shortened displacements in other code.

The [80386 source window](../reference/profiles/x86.md#intel-80386)
depends on the code default. [Operand size](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=235)
selects IP or EIP for a taken [Jcc](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=317)
or [JMP](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=319)
and the [CALL](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=275)
return offset. For a 32-bit CALL that fits in a 16-bit code window,
[code16_save_iff](lean/Proofs/Segmented.lean) proves that truncating the
return offset to IP changes the result exactly when the last byte is
at 0xffff. The saved offset there is 0x10000.
[LOOP](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=340)
selects CX or ECX by address size. The [comparison](compare/addresses/intel.rs)
checks short JNE, JMP and LOOP, near CALL, JMP and JNE, with neither
prefix, 66, 67 and both orders of the pair. It uses all short fields,
all 16-bit CALL fields at one 32-bit placement with 66, and bit cases
for other near forms. Source overruns must fail both encoding and decoding.

Kani checks both NEC near CALL paths for every CS, IP and signed word.
The [V30 harness](kani/variable/x86.rs) calls the public semantic API.
The [V30MZ harnesses](../crates/v30mz/src/semantics/proofs.rs) split the
check at the instruction value. For every displacement, `validate_call`
requires the public constructor to return exactly the requested native
CALL form and displacement. Starting with that representation,
`call_relative` checks E8 followed by the little-endian displacement,
the profile's opcode gate and the public `V30Mz::semantics` result.
The differential checks exercise construction and semantics together.
See [condition checks](condition-kani.md#variable) for Jcc inputs,
profile admission and interrupt deferral.

The [80386 harnesses](kani/intel.rs) use 66-prefixed CALL rel32
in 16-bit code and all 16 forms of 66-prefixed Jcc rel8 in 32-bit code.
Both vary CS and every displacement of the selected width.

- The public encoder checks use every 32-bit starting offset. They check
  exact bytes, effective operand and address sizes, and the error on a
  source overrun. Bounds of seven and four include the termination check
  after comparing the six and three instruction bytes.
- The [edge proofs](../crates/i386/src/semantics/proofs.rs) use the
  corresponding lengths at every fitting source. For CALL they check
  the end offset and both addresses produced by
  [call_edges](../crates/i386/src/semantics.rs). For JNE they check the
  complete control flow. A separate property checks the offset calculation
  for any 32-bit end offset and signed 32-bit delta, both offset widths
  and both SS sizes. The public comparison checks the final CALL action,
  including the absence of a fallthrough and a delay slot.

These checks address static targets and successor state. They do not
resolve segment descriptors, run the instructions or inspect a system
memory map.
