# Checking the meaning of an encoding

[Verification](README.md) · [Source requirements](../CONTRIBUTING.md#source-work) · [MIPS profile details](../reference/profiles/mips.md)

A decoder and encoder can exchange two instructions and still return the
original bytes on every round trip. Start with an instruction diagram,
a byte sequence at a known PC, and a separately constructed typed operand
tuple. [The shared check](pair.rs) checks the form and encodes that tuple, decodes the
supplied bytes, and checks the decoded instruction and consumed byte span.
It never feeds one result into the other check. See [mode and operand
products](modes.md) for additional inputs and alias checks.

For example, [SH-4 FCNVSD and FCNVDS](../crates/sh4/tests/source_conversions.rs)
have opposite FPUL directions. The word `0xF0AD` in double precision must
select FCNVSD even if the two functions agree on a different spelling.

## Running the checks

```sh
verification/check.sh identity
verification/check.sh fields
verification/check.sh kani core
verification/check.sh kani risc
```

The first command uses only Rust. It includes the per-crate source fixtures
listed in [check.sh](check.sh). The second builds and audits the Lean
models and runs the [field comparisons](#field-models). Both are included
in `verification/check.sh compare`. Kani installation and group selection
are documented in the [verification guide](README.md#run-the-checks).

## Source coverage

These are finite domains. Rows may repeat a word in different profiles
or contexts. A row covers the specified operand choices, including any
deliberate asymmetry between registers, displacement bytes and immediates.
It does not establish correctness of all aliases, extension words, runtime
state, exceptions or physical device behavior.

| CPU and tests | Independent source and scope |
| --- | --- |
| [ARM7TDMI and ARM946E-S](identity/arm.rs) | [ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf), A3–A7. ARM ALU, shifts, multiplication, transfers and ARMv5TE additions. Thumb register, stack, literal and branch fields. [System forms](identity/arm/system.rs) include PSR masks, CDP, MCR/MRC, LDC/STC, unconditional variants and ARMv5TE MCRR/MRRC. |
| [RP2A03](../crates/rp2a03/tests/source_opcode_matrix.rs), [HuC6280](../crates/huc6280/tests/manual_opcode_matrix.rs), [W65C816](../crates/w65c816/tests/wdc_opcode_matrix.rs) | All 256 selectors against the cited MOS, Hudson and WDC matrices. Four WDC M/X widths. The NES fixture separates documented selectors from the NESdev supplement. [Additional pairs](identity/mos.rs) include the two bank bytes of MVN/MVP. |
| [SM83](identity/game_boy.rs) | Nintendo Game Boy Programming Manual and [Pan Docs](https://gbdev.io/pandocs/CPU_Instruction_Set.html). 244 unprefixed instructions and all 256 CB operations. |
| [Z80](identity/zilog.rs) | [Zilog UM0080](https://www.zilog.com/docs/z80/um0080.pdf), documented primary, CB, ED and index forms. Includes displaced DD/FD CB operations and [DD/FD 29 spelling](../crates/z80/tests/encoding_boundaries.rs). |
| [MC68000](identity/m68k.rs) | [Programmer’s Reference §4](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf) and original MC68000 addressing restrictions. Exactly one pair per 45,816 admitted first words, selected extensions, single-bit MOVEM masks in both orders. The [first-word classifier](../crates/m68000/tests/manual_first_word_space.rs) also checks the rejected part of the 65,536-word space. |
| [SH-2](identity/superh.rs) and [SH-4](../crates/sh4/tests/source_conversions.rs) | [SH-2 appendix A](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual), all 53,752 admitted words. [SH-4 §§9.28–9.29](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=182), conversion selectors and precision restrictions. |
| [TLCS-900/H](identity/tlcs.rs) | Toshiba [addressing](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG) and [CPU900H tables](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG). Prefix vs second-byte register roles, immediate order, address and condition fields. |
| [V30 and V30MZ](identity/nec.rs) | NEC [V Series](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction) and [V30MZ Appendix A](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary). ModR/M direction, width, shifts, conditions, flags, strings, ports, direct transfers. V30 native extensions are checked separately. |
| [80386](identity/intel.rs) | [Intel PRM, ch. 17 and Appendix A](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf). Code16 and Code32, size overrides, SIB, special registers, conditions and [groups 1–8](identity/intel/groups.rs). Canonical choices where multiple byte strings can name an instruction. |
| [V810](identity/v810.rs) | [NEC U10082, formats I–VII](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf). Integer and floating operations, transfer widths, bit strings, system registers, control and displacement fields. |
| [Gekko and 750CL](identity/powerpc.rs) | IBM [Gekko](https://doc.kodewerx.org/documents/gekko_user_manual.pdf) and [750CL](https://fail0verflow.com/media/files/ppc_750cl.pdf) opcode tables. Distinct arithmetic and storage operands, paired singles, all split SPR and TBR selectors with access direction. See the test for table errata. |
| [PSX R3000A](identity/psx.rs) | [R30xx Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf) and [PSX-SPX](https://psx-spx.consoledev.net/geometrytransformationenginegte/). Integer and coprocessor fields. GTE function identities with variation of the ignored command fields. |
| [VR4300](identity/mips_fields.rs) | [NEC U10504, ch. 16–17](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf). Integer, memory, [floating conversions and comparisons](identity/mips_float.rs) under both FR settings. |
| [Allegrex](identity/vfpu.rs) | [PSP FPU](https://github.com/Decompollaborate/rabbitizer/files/14950191/FPU-Instruction_Manual-English.pdf), [VFPU Instruction Manual](https://github.com/Decompollaborate/rabbitizer/files/11356335/VFPU-Instruction_Manual-English.pdf) and [VFPU User’s Manual](https://github.com/Decompollaborate/rabbitizer/files/11356333/VFPU-Users_Manual-English.pdf). Rounding, predicates, vectors, matrices, prefixes and split fields. [Integer extensions](identity/mips_fields.rs) include bit position and size. |
| [R5900](identity/ps2_mmi.rs) | [EE Core Manual](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf) and [VU Manual](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf). MMI, COP1 and [VU0 macro](identity/ps2.rs) fields. MTLO1 follows §7.2.1, since the individual diagram repeats MTHI1. |

## Field models

[Lean](lean/Proofs/CodecFields.lean) relates named operands to bit slices
in both directions. [The generator](lean/CodecCases.lean) emits 54,720
rows. [Rust](compare/fields.rs) checks the entire input schedule and the
absence of extra rows. Each family also has a symbolic encoding check.

| Family | Stream and additional checks |
| --- | --- |
| [Thumb MUL](arm-multiply.md) | 64 rows. Check each pair of low registers, a zero shift, the corresponding ARM MULS and an ARM square on ARM7TDMI and ARM946E-S. [Kani risc](kani/risc/arm.rs) checks the six Thumb operand bits. |
| [VMMUL](../crates/allegrex/tests/vmmul.rs) | 384 rows. All 128 left selectors for each of P, T and Q, with the other two banks distinct. VS transposes the block using the [Sony size rules](../reference/profiles/allegrex-vfpu.md#vmmul). [Kani core](kani/vmmul.rs) varies all three seven-bit selectors. This covers wire fields, including combinations outside canonical assembly spellings. |
| [PEXT5, PPAC5, PLZCW](../crates/r5900/tests/mmi_register_fields.rs) | 3,072 rows. For every register pair, check the selected source and reject all 31 nonzero values of the other source field. [Kani risc](kani/risc/identity.rs) checks all encoded register pairs. |
| [VR4300 C.cond.fmt](../crates/vr4300/tests/profile_census.rs) | 32,768 rows. Two formats, 16 predicates, 32 × 32 register pairs. Check both FR modes and all 32 values of bits 10–6. [Kani risc](kani/risc/identity.rs) checks encoding, decoding and rejection over the same fields. |
| [TLCS-900/H LDC](lean/Proofs/ControlRegisters.lean) | 12,288 rows. Three widths × eight compact registers × 256 control codes × two directions. [Kani variable](kani/variable/control.rs) fixes compact register 7 and checks each width separately. |
| [PS1 COP0](lean/Proofs/MipsControl.lean) | 2,048 transfer rows. Vary the old ExcCode to test the input retained by MTC0. Two [explicit exception rows](compare/fields/mips_control.rs) vary Sw and distinguish possible from required TAR writes. [Kani core](kani/branch/mips.rs) checks arbitrary diagnostic codes and rejects nonzero reserved transfer bits. |
| [EE CFC2 and CTC2](lean/Proofs/MipsControl.lean) | 4,096 rows. All register pairs, directions and interlock settings. [Kani risc](kani/risc/identity.rs) checks selector availability, construction and bytes. [The VU product](modes/vu.rs) covers decoding. |

The Lean results concern the stated arithmetic and register layout definitions. Rust comparisons
connect those definitions to the public API on the listed inputs. Kani
uses symbolic operands and explicit byte formulas with unwinding checks
enabled. The [predicate names](predicates/vr.rs) are shared by the Rust
comparison and Kani. The [independent COP1 tests](identity/mips_float.rs)
also assign a literal function number to each name.

## Byte and word operands

The [RP2A03](../crates/rp2a03/tests/source_opcode_matrix.rs) and
[HuC6280](../crates/huc6280/tests/manual_opcode_matrix.rs) tables
give the selector and operand form independently. For each accepted
selector, check the exact operand bytes through raw and placed owned
encoding, both borrowed encoders and source borrowing.
[RP2A03 Kani checks](kani/mos.rs) take NOP, LDA immediate, LDA absolute
and BNE as representatives of the four operand layouts, with any byte,
word or signed displacement. The [HuC6280 checks](variable.md#z80-and-huc6280)
vary three words simultaneously for each block transfer.

## Caller storage

[Source borrowing](../reference/decoding.md) is checked with the same
independent inputs. Append an unrelated suffix and check the typed
value, consumed bytes, start pointer, callback count and return value.
Try every shorter prefix and require rejection without a callback.
A separate repeated REP MOVSW case on V30 and V30MZ consumes three
source bytes even though the canonical spelling takes two.

[One independent typed fixture per profile](identity/inline.rs) checks the
owned result and the [caller-storage methods](../reference/encoding.md)
against explicit bytes. The check covers 31 placed profiles, including
all four SH-4 modes, and 24 unplaced profiles. Each valid input must
call the receiver exactly once and return its value. Destination capacities
range from zero through one byte of extra room, with guard bytes on both
sides. These are representative cases. The test does not observe the
allocator or establish correctness of all encodings. See the
[Thumb symbolic checks](risc.md#arm7tdmi-thumb-encoding) for arbitrary
operands and placement on selected forms.

```sh
cargo test --locked --manifest-path verification/Cargo.toml --features profiles --test identity inline::
```

In `verification/check.sh kani core`, the [symbolic copy check](../crates/typed-isa-core/src/encoding/proofs.rs)
uses every length from 1 to 15, including the 80386 maximum. It observes
an arbitrary lane of the destination and two guards for any source and
initial contents and each capacity from 0 to 16. This domain bounds the
proof. The generic API itself imposes no 15-byte limit.
